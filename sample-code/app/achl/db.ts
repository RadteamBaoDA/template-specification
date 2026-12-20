import { DatabaseSync } from "node:sqlite";

// Every ACHL table from design §7.3 except `sessions` (which lives in app/store.ts). `scope` is on every learning table.
export const ACHL_SCHEMA = `
CREATE TABLE IF NOT EXISTS achl_template (
  scope TEXT NOT NULL, id TEXT NOT NULL, revision INTEGER NOT NULL, body TEXT NOT NULL, created_at INTEGER NOT NULL,
  PRIMARY KEY (scope, id, revision)
);
CREATE TABLE IF NOT EXISTS achl_fixture (
  scope TEXT NOT NULL, id TEXT NOT NULL, revision INTEGER NOT NULL, family TEXT NOT NULL, codes TEXT NOT NULL,
  grp TEXT, split TEXT NOT NULL, digest TEXT NOT NULL, generator_seed INTEGER, body TEXT,
  PRIMARY KEY (scope, id, revision)
);
CREATE TABLE IF NOT EXISTS achl_catalog_item (
  scope TEXT NOT NULL, item_ref TEXT NOT NULL, kind TEXT NOT NULL, sha256 TEXT NOT NULL, bytes INTEGER NOT NULL,
  profile TEXT NOT NULL, language TEXT, triggers TEXT, status TEXT NOT NULL, origin_study TEXT,
  PRIMARY KEY (scope, item_ref)
);
CREATE TABLE IF NOT EXISTS achl_release (
  scope TEXT NOT NULL, digest TEXT NOT NULL, parent TEXT, cell TEXT NOT NULL, manifest TEXT NOT NULL,
  item_ids TEXT NOT NULL, risk_class TEXT NOT NULL, status TEXT NOT NULL, study_id TEXT, evaluation_id TEXT,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (scope, digest)
);
CREATE TABLE IF NOT EXISTS achl_deployment (
  scope TEXT NOT NULL, cell TEXT NOT NULL, revision INTEGER NOT NULL, stable_digest TEXT, candidate_digest TEXT,
  cohort_salt TEXT NOT NULL, percent INTEGER NOT NULL, stage_started_at INTEGER, previous_stable_digest TEXT,
  policy TEXT, threshold_profile TEXT NOT NULL,
  PRIMARY KEY (scope, cell)
);
CREATE TABLE IF NOT EXISTS achl_assignment (
  scope TEXT NOT NULL, run_id TEXT NOT NULL, cell TEXT NOT NULL, release_digest TEXT NOT NULL, arm TEXT NOT NULL,
  bucket INTEGER NOT NULL, origin TEXT NOT NULL CHECK (origin IN ('user', 'eval', 'sweep', 'synthetic_traffic')),
  assigned_at INTEGER NOT NULL,
  PRIMARY KEY (scope, run_id)
);
CREATE TABLE IF NOT EXISTS achl_run (
  scope TEXT NOT NULL, run_id TEXT NOT NULL, attempt INTEGER NOT NULL, generation INTEGER NOT NULL, epoch INTEGER NOT NULL,
  lease_owner TEXT, lease_expires_at INTEGER, sandbox_ids TEXT, snapshot_digests TEXT, terminal_state TEXT,
  PRIMARY KEY (scope, run_id, attempt)
);
CREATE TABLE IF NOT EXISTS achl_receipt (
  scope TEXT NOT NULL, run_id TEXT NOT NULL, accepted_attempt INTEGER NOT NULL, generation INTEGER, outcome TEXT NOT NULL, code TEXT,
  first_code TEXT, projection TEXT, idempotency_key TEXT NOT NULL, created_at INTEGER NOT NULL,
  PRIMARY KEY (scope, run_id)
);
CREATE TABLE IF NOT EXISTS achl_outbox (
  id INTEGER PRIMARY KEY AUTOINCREMENT, scope TEXT NOT NULL, receipt_run_id TEXT NOT NULL,
  created_at INTEGER NOT NULL, processed_at INTEGER
);
CREATE TABLE IF NOT EXISTS achl_gap (
  id INTEGER PRIMARY KEY AUTOINCREMENT, scope TEXT NOT NULL, cell TEXT NOT NULL, reason_code TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS achl_bucket (
  scope TEXT NOT NULL, cell TEXT NOT NULL, release_digest TEXT NOT NULL, cohort INTEGER NOT NULL,
  origin TEXT NOT NULL CHECK (origin IN ('user', 'eval', 'sweep', 'synthetic_traffic')),
  day TEXT NOT NULL, code TEXT NOT NULL, outcome TEXT NOT NULL, runs INTEGER NOT NULL DEFAULT 0,
  usage_known_runs INTEGER NOT NULL DEFAULT 0, sum_value REAL NOT NULL DEFAULT 0, histogram TEXT,
  revision INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (scope, cell, release_digest, cohort, origin, day, code, outcome)
);
CREATE TABLE IF NOT EXISTS achl_study (
  scope TEXT NOT NULL, id TEXT NOT NULL, cell TEXT NOT NULL, parent_digest TEXT NOT NULL DEFAULT '', code TEXT NOT NULL,
  window_end TEXT NOT NULL, fixture_revision INTEGER NOT NULL, lease_owner TEXT, lease_expires_at INTEGER,
  status TEXT NOT NULL, seed INTEGER, split TEXT, spend_micro INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (scope, id)
);
CREATE TABLE IF NOT EXISTS achl_budget (
  scope TEXT NOT NULL, kind TEXT NOT NULL, ceiling_micro INTEGER NOT NULL,
  PRIMARY KEY (scope, kind)
);
CREATE TABLE IF NOT EXISTS achl_charge (
  id INTEGER PRIMARY KEY AUTOINCREMENT, scope TEXT NOT NULL, study_id TEXT NOT NULL, kind TEXT NOT NULL,
  amount_micro INTEGER NOT NULL, created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS achl_evaluation (
  scope TEXT NOT NULL, id TEXT NOT NULL, study_id TEXT NOT NULL, arm TEXT NOT NULL, fixture_id TEXT NOT NULL,
  seed INTEGER NOT NULL, attempt INTEGER NOT NULL, pinned_identities TEXT NOT NULL, verdicts TEXT,
  cost_micro INTEGER NOT NULL DEFAULT 0, score_status TEXT, accepted INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (scope, id)
);
CREATE TABLE IF NOT EXISTS achl_suite_result (
  scope TEXT NOT NULL, suite TEXT NOT NULL, cell TEXT NOT NULL, candidate TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('PASS', 'FAIL', 'BLOCKED_LICENSE', 'BLOCKED_INFRA', 'UNSUPPORTED_DOMAIN', 'MISSING')),
  proof TEXT, retries INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (scope, suite, cell, candidate)
);
CREATE TABLE IF NOT EXISTS achl_audit (
  id INTEGER PRIMARY KEY AUTOINCREMENT, scope TEXT NOT NULL, actor TEXT NOT NULL, policy TEXT, reasons TEXT,
  digests TEXT, revision INTEGER, created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS achl_route (
  scope TEXT NOT NULL, provider_id TEXT NOT NULL, route_revision INTEGER NOT NULL, capabilities TEXT,
  local_only INTEGER NOT NULL DEFAULT 0, region TEXT, token_bound INTEGER, qualification TEXT,
  PRIMARY KEY (scope, provider_id, route_revision)
);
CREATE TABLE IF NOT EXISTS achl_model_role (
  scope TEXT NOT NULL, role TEXT NOT NULL CHECK (role IN ('editor', 'selector')), provider_id TEXT NOT NULL,
  PRIMARY KEY (scope, role)
);
CREATE TABLE IF NOT EXISTS learning_slot (
  id INTEGER PRIMARY KEY CHECK (id = 1), holder TEXT, acquired_at INTEGER
);
CREATE TABLE IF NOT EXISTS achl_file (
  scope TEXT NOT NULL, id TEXT PRIMARY KEY, owner TEXT NOT NULL, name TEXT, conversation_id TEXT,
  role TEXT NOT NULL CHECK (role IN ('input', 'output')), run_id TEXT, sha256 TEXT NOT NULL, size INTEGER NOT NULL,
  content_type TEXT, scan_status TEXT NOT NULL, scan_findings TEXT, scanner_versions TEXT, released_by TEXT,
  created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS achl_feedback (
  scope TEXT NOT NULL, run_id TEXT PRIMARY KEY, vote TEXT NOT NULL CHECK (vote IN ('up', 'down')),
  reason TEXT CHECK (reason IS NULL OR reason IN ('wrong_result', 'missing_part', 'bad_format', 'other')),
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS achl_feedback_daily (
  scope TEXT NOT NULL, cell TEXT NOT NULL, release_digest TEXT NOT NULL, day TEXT NOT NULL,
  vote TEXT NOT NULL,
  reason TEXT NOT NULL CHECK (reason IN ('wrong_result', 'missing_part', 'bad_format', 'other', 'none')), -- 'none' = no reason
  n INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (scope, cell, release_digest, day, vote, reason)
);
CREATE UNIQUE INDEX IF NOT EXISTS achl_study_natural ON achl_study(scope, cell, parent_digest, code, window_end, fixture_revision);
-- live study statuses: 'leased' (claimed, running) and 'reproduced' (confirmed, awaiting evaluation); one live study per (scope, cell)
CREATE UNIQUE INDEX IF NOT EXISTS achl_study_live ON achl_study(scope, cell) WHERE status IN ('leased', 'reproduced');
CREATE UNIQUE INDEX IF NOT EXISTS achl_evaluation_natural ON achl_evaluation(scope, study_id, arm, fixture_id, seed, attempt);
CREATE TRIGGER IF NOT EXISTS achl_audit_append_only BEFORE UPDATE ON achl_audit
BEGIN SELECT RAISE(ABORT, 'append-only'); END;
CREATE TABLE IF NOT EXISTS achl_projection_expiry (
  scope TEXT NOT NULL, run_id TEXT NOT NULL, expired_at INTEGER NOT NULL,
  PRIMARY KEY (scope, run_id)
);
-- Task 11 (additive): charges whose cost was unknown, and per-route prices used to cost a charge.
CREATE TABLE IF NOT EXISTS achl_charge_unknown (
  id INTEGER PRIMARY KEY AUTOINCREMENT, scope TEXT NOT NULL, study_id TEXT NOT NULL, kind TEXT NOT NULL, created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS achl_charge_reconcile (
  unknown_id INTEGER PRIMARY KEY, amount_micro INTEGER, reconciled_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS achl_route_price (
  scope TEXT NOT NULL, provider_id TEXT NOT NULL, route_revision INTEGER NOT NULL,
  input_usd_per_mtok REAL NOT NULL, output_usd_per_mtok REAL NOT NULL,
  PRIMARY KEY (scope, provider_id, route_revision)
);
CREATE TABLE IF NOT EXISTS achl_meta (
  key TEXT PRIMARY KEY, value TEXT NOT NULL
);
`;

// Opens an ACHL database with WAL and a busy timeout, creates the schema if missing and adds the columns older databases lack (additive; existing databases may keep tables the schema no longer creates).
/** What a route without a stored context_window / max_output_tokens is launched with. */
export const DEFAULT_CONTEXT_WINDOW = 128_000;
export const DEFAULT_MAX_OUTPUT_TOKENS = 8192;

export function openAchlDb(path: string): DatabaseSync {
  const db = new DatabaseSync(path);
  try {
    // busy_timeout first: switching to WAL needs a lock that another connection may briefly hold.
    db.exec("PRAGMA busy_timeout=5000");
    // SQLite does not invoke the busy handler when switching journal mode, so retry "database is locked" ourselves.
    let mode = "";
    for (let i = 0; ; i++) {
      try {
        mode = (db.prepare("PRAGMA journal_mode=WAL").get() as { journal_mode: string }).journal_mode;
        break;
      } catch (err) {
        if (i >= 50 || !/locked|busy/i.test(String(err))) throw err;
        Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 100);
      }
    }
    if (mode !== "wal" && mode !== "memory") throw new Error("achl_wal_unavailable");
    db.exec(ACHL_SCHEMA);
    // Task 10 (additive): a database created before achl_file.name existed gets the column.
    const cols = db.prepare("PRAGMA table_info(achl_file)").all() as { name: string }[];
    if (!cols.some((c) => c.name === "name")) db.exec("ALTER TABLE achl_file ADD COLUMN name TEXT");
    // I-2 (additive): the model attested when a route was qualified; NULL (legacy / direct inserts) = not pinned.
    const rcols = db.prepare("PRAGMA table_info(achl_route)").all() as { name: string }[];
    if (!rcols.some((c) => c.name === "model_id")) db.exec("ALTER TABLE achl_route ADD COLUMN model_id TEXT");
    // Model limits of a route (additive): NULL = not set, the solver gets DEFAULT_CONTEXT_WINDOW / DEFAULT_MAX_OUTPUT_TOKENS.
    if (!rcols.some((c) => c.name === "context_window")) db.exec("ALTER TABLE achl_route ADD COLUMN context_window INTEGER");
    if (!rcols.some((c) => c.name === "max_output_tokens")) db.exec("ALTER TABLE achl_route ADD COLUMN max_output_tokens INTEGER");
    // Image record (additive): the sandbox and checker image references a release was created with; NULL = created before this column.
    const relCols = db.prepare("PRAGMA table_info(achl_release)").all() as { name: string }[];
    if (!relCols.some((c) => c.name === "images")) db.exec("ALTER TABLE achl_release ADD COLUMN images TEXT");
    return db;
  } catch (e) {
    db.close();
    throw e;
  }
}

// Runs fn inside BEGIN IMMEDIATE ... COMMIT; any throw rolls back and rethrows.
// Nested calls join the open transaction: the outermost one commits or rolls back for all of them.
const inTx = new WeakSet<DatabaseSync>();
export function tx<T>(db: DatabaseSync, fn: () => T): T {
  if (inTx.has(db)) return fn();
  db.exec("BEGIN IMMEDIATE");
  inTx.add(db);
  try {
    const result = fn();
    db.exec("COMMIT");
    return result;
  } catch (err) {
    try {
      db.exec("ROLLBACK");
    } catch {
      // keep the original error
    }
    throw err;
  } finally {
    inTx.delete(db);
  }
}

// True when the file already holds the ACHL schema (the audit table), without creating anything.
export function hasAchlSchema(path: string): boolean {
  let probe: DatabaseSync | undefined;
  try {
    probe = new DatabaseSync(path, { readOnly: true });
    return probe.prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'achl_audit'").get() !== undefined;
  } catch {
    return false;
  } finally {
    probe?.close();
  }
}

export function nowMs(): number {
  return Date.now();
}
