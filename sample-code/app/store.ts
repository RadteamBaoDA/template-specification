import { createCipheriv, createDecipheriv, randomBytes, randomUUID } from "node:crypto";
import { mkdirSync } from "node:fs";
import { dirname } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { isBaseUrlAllowed, type Settings } from "./config.js";

// Error with a stable machine code only. Never carries input values.
export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
  ) {
    super(code);
  }
}

export interface PublicProvider {
  id: string;
  name: string;
  baseUrl: string;
  model: string;
  hasKey: boolean;
  envManaged: boolean; // seeded from AGENT_MODELS: the UI must not edit or delete it
}

// Internal use only (proxy). Never returned by any management route.
export interface ResolvedProvider {
  id: string;
  name: string;
  baseUrl: string;
  model: string;
  apiKey: string | null;
}

export interface ProviderPatch {
  name?: string;
  baseUrl?: string;
  model?: string;
  apiKey?: string | null;
}

interface ProviderRow {
  id: string;
  name: string;
  base_url: string;
  model: string;
  api_key_iv: Uint8Array | null;
  api_key_tag: Uint8Array | null;
  api_key_ct: Uint8Array | null;
  env_managed: number;
}

const SCHEMA = `
CREATE TABLE IF NOT EXISTS providers (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  base_url TEXT NOT NULL,
  model TEXT NOT NULL,
  api_key_iv BLOB,
  api_key_tag BLOB,
  api_key_ct BLOB
);
CREATE TABLE IF NOT EXISTS active_slot (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  sessionId TEXT NOT NULL,
  providerId TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions (
  id TEXT PRIMARY KEY,
  provider_id TEXT,
  model_label TEXT NOT NULL,
  prompt TEXT NOT NULL,
  status TEXT NOT NULL,
  outcome TEXT,
  cleanup TEXT,
  error_code TEXT,
  sandbox_id TEXT,
  created_at INTEGER NOT NULL,
  deadline INTEGER,
  create_requested_at INTEGER,
  finished_at INTEGER
);
CREATE TABLE IF NOT EXISTS events (
  session_id TEXT NOT NULL,
  seq INTEGER NOT NULL,
  type TEXT NOT NULL,
  data TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (session_id, seq)
);
CREATE TABLE IF NOT EXISTS pending_interactions (
  session_id TEXT NOT NULL,
  request_id TEXT NOT NULL,
  kind TEXT NOT NULL,
  decisions TEXT NOT NULL,
  choices TEXT NOT NULL,
  multi_select INTEGER NOT NULL DEFAULT 0,
  allow_free_text INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (session_id, request_id)
);
`;

export interface InteractionRecord {
  requestId: string;
  kind: string;
  status: string;
  decisions: string[];
  choices: { id: string; label: string }[];
  multiSelect: boolean;
  allowFreeText: boolean;
}

export type RunStatus = "starting" | "running" | "waiting" | "cleaning" | "completed" | "failed" | "cancelled";
export type Cleanup = "pending" | "done";
// Sanitized, secret-free reason a cleanup is still pending (shown to the operator).
export type CleanupReason = "opensandbox_unreachable" | "destroy_unconfirmed" | "ambiguous_create_wait";

export interface SessionRecord {
  id: string;
  providerId: string | null;
  modelLabel: string;
  prompt: string;
  status: RunStatus;
  outcome: string | null;
  cleanup: Cleanup | null;
  cleanupReason: CleanupReason | null;
  errorCode: string | null;
  sandboxId: string | null;
  deadline: number | null;
  createRequestedAt: number | null;
  createdAt: number;
  finishedAt: number | null;
  profile: "chat" | "achl";
  achlRunId: string | null;
}

export interface StoredEvent {
  seq: number;
  type: string;
  data: unknown;
}

interface SessionRow {
  id: string;
  provider_id: string | null;
  model_label: string;
  prompt: string;
  status: RunStatus;
  outcome: string | null;
  cleanup: Cleanup | null;
  cleanup_reason: CleanupReason | null;
  error_code: string | null;
  sandbox_id: string | null;
  deadline: number | null;
  create_requested_at: number | null;
  created_at: number;
  finished_at: number | null;
  profile: "chat" | "achl" | null;
  achl_run_id: string | null;
}

export class ProviderStore {
  private readonly db: DatabaseSync;

  constructor(
    dbPath: string,
    private readonly masterKey: Buffer,
    private readonly allowlist: Pick<Settings, "allowedBaseUrls" | "trustedLocalUrls">,
  ) {
    mkdirSync(dirname(dbPath), { recursive: true });
    this.db = new DatabaseSync(dbPath);
    this.db.exec("PRAGMA busy_timeout=5000"); // the file is shared with the ACHL connection
    this.db.exec(SCHEMA);
    this.migrate();
  }

  // Additive, versioned: columns added after v1 are created only when missing; then user_version advances.
  private migrate(): void {
    const version = (this.db.prepare("PRAGMA user_version").get() as { user_version: number }).user_version;
    if (version < 3) {
      this.addColumnIfMissing("sessions", "create_requested_at", "INTEGER");
      this.addColumnIfMissing("pending_interactions", "multi_select", "INTEGER NOT NULL DEFAULT 0");
      this.addColumnIfMissing("pending_interactions", "allow_free_text", "INTEGER NOT NULL DEFAULT 0");
      this.addColumnIfMissing("sessions", "cleanup_reason", "TEXT");
      this.db.exec("PRAGMA user_version = 3");
    }
    // v4: existing rows get the DEFAULT 'chat' when the column is added; ACHL run link stays NULL.
    if (version < 4) {
      this.addColumnIfMissing("sessions", "profile", "TEXT DEFAULT 'chat'");
      this.addColumnIfMissing("sessions", "achl_run_id", "TEXT");
      this.db.exec("PRAGMA user_version = 4");
    }
    // v5: providers seeded from AGENT_MODELS are env-managed; a UI-created provider with the same name is never overwritten.
    if (version < 5) {
      this.addColumnIfMissing("providers", "env_managed", "INTEGER NOT NULL DEFAULT 0");
      this.db.exec("PRAGMA user_version = 5");
    }
  }

  private addColumnIfMissing(table: string, column: string, definition: string): void {
    const cols = this.db.prepare(`PRAGMA table_info(${table})`).all() as unknown as { name: string }[];
    if (!cols.some((c) => c.name === column)) this.db.exec(`ALTER TABLE ${table} ADD COLUMN ${column} ${definition}`);
  }

  close(): void {
    this.db.close();
  }

  // Marks an existing session as an ACHL run; the slot, events and SSE are reused as-is.
  setAchlRun(sessionId: string, achlRunId: string): void {
    const r = this.db.prepare("UPDATE sessions SET profile = 'achl', achl_run_id = ? WHERE id = ?").run(achlRunId, sessionId);
    if (r.changes === 0) throw new ApiError(404, "session_not_found");
  }

  listPublic(): PublicProvider[] {
    const rows = this.db.prepare("SELECT * FROM providers ORDER BY rowid").all() as unknown as ProviderRow[];
    return rows.map(toPublic);
  }

  create(input: { name: string; baseUrl: string; model: string; apiKey: string | null }): PublicProvider {
    return this.tx(() => {
      this.assertNameFree(input.name, null);
      const id = randomUUID();
      const enc = input.apiKey === null ? null : this.encrypt(input.apiKey, id, input.baseUrl);
      this.db
        .prepare(
          "INSERT INTO providers (id, name, base_url, model, api_key_iv, api_key_tag, api_key_ct) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .run(id, input.name, input.baseUrl, input.model, enc?.iv ?? null, enc?.tag ?? null, enc?.ct ?? null);
      return toPublic(this.row(id));
    });
  }

  /** Boot seeding of an AGENT_MODELS entry: insert, or refresh a provider that an earlier boot created. Refuses a provider made any other way. */
  upsertEnvProvider(input: { name: string; baseUrl: string; model: string; apiKey: string | null }): string {
    return this.tx(() => {
      const cur = this.db.prepare("SELECT id, env_managed FROM providers WHERE name = ?").get(input.name) as { id: string; env_managed: number } | undefined;
      if (cur && cur.env_managed !== 1) throw new Error(`env model ${input.name}: a provider with this name already exists and is not env-managed; rename one of them`);
      const id = cur?.id ?? randomUUID();
      const enc = input.apiKey === null ? null : this.encrypt(input.apiKey, id, input.baseUrl);
      if (cur) {
        this.db
          .prepare("UPDATE providers SET base_url = ?, model = ?, api_key_iv = ?, api_key_tag = ?, api_key_ct = ? WHERE id = ?")
          .run(input.baseUrl, input.model, enc?.iv ?? null, enc?.tag ?? null, enc?.ct ?? null, id);
      } else {
        this.db
          .prepare("INSERT INTO providers (id, name, base_url, model, api_key_iv, api_key_tag, api_key_ct, env_managed) VALUES (?, ?, ?, ?, ?, ?, ?, 1)")
          .run(id, input.name, input.baseUrl, input.model, enc?.iv ?? null, enc?.tag ?? null, enc?.ct ?? null);
      }
      return id;
    });
  }

  envManagedNames(): string[] {
    return (this.db.prepare("SELECT name FROM providers WHERE env_managed = 1 ORDER BY rowid").all() as { name: string }[]).map((r) => r.name);
  }

  /** Boot check, before anything listens: an env model name must not collide with a provider made another way. */
  assertEnvNamesFree(names: string[]): void {
    for (const name of names) {
      const cur = this.db.prepare("SELECT env_managed FROM providers WHERE name = ?").get(name) as { env_managed: number } | undefined;
      if (cur && cur.env_managed !== 1) throw new Error(`env model ${name}: a provider with this name already exists and is not env-managed; rename one of them`);
    }
  }

  private assertNotEnvManaged(id: string): void {
    if ((this.db.prepare("SELECT env_managed FROM providers WHERE id = ?").get(id) as { env_managed: number } | undefined)?.env_managed === 1) throw new ApiError(409, "env_managed");
  }

  update(id: string, patch: ProviderPatch): PublicProvider {
    return this.tx(() => {
      const current = this.row(id);
      this.assertNotEnvManaged(id);
      this.assertNotReserved(id);
      const baseUrlChanged = patch.baseUrl !== undefined && patch.baseUrl !== current.base_url;
      // A changed URL must never keep the previous credential: the caller decides explicitly.
      if (baseUrlChanged && patch.apiKey === undefined) throw new ApiError(422, "key_decision_required");
      if (patch.name !== undefined) this.assertNameFree(patch.name, id);

      let iv = current.api_key_iv;
      let tag = current.api_key_tag;
      let ct = current.api_key_ct;
      if (patch.apiKey === null) {
        iv = tag = ct = null;
      } else if (typeof patch.apiKey === "string") {
        const enc = this.encrypt(patch.apiKey, id, patch.baseUrl ?? current.base_url);
        iv = enc.iv;
        tag = enc.tag;
        ct = enc.ct;
      }

      this.db
        .prepare("UPDATE providers SET name = ?, base_url = ?, model = ?, api_key_iv = ?, api_key_tag = ?, api_key_ct = ? WHERE id = ?")
        .run(
          patch.name ?? current.name,
          patch.baseUrl ?? current.base_url,
          patch.model ?? current.model,
          iv,
          tag,
          ct,
          id,
        );
      return toPublic(this.row(id));
    });
  }

  delete(id: string): void {
    this.tx(() => {
      this.row(id);
      this.assertNotEnvManaged(id);
      this.assertNotReserved(id);
      this.db.prepare("DELETE FROM providers WHERE id = ?").run(id);
    });
  }

  resolve(id: string): ResolvedProvider {
    const row = this.row(id);
    // The operator may have removed this endpoint since it was saved.
    if (!isBaseUrlAllowed(row.base_url, this.allowlist)) throw new Error("provider endpoint is no longer allowed");
    return {
      id: row.id,
      name: row.name,
      baseUrl: row.base_url,
      model: row.model,
      apiKey: row.api_key_ct === null ? null : this.decrypt(row),
    };
  }

  // Reserve: provider pinned and the single slot taken in one transaction, or nothing changes.
  reserveSession(providerId: string, prompt: string): string {
    return this.tx(() => {
      const provider = this.row(providerId);
      if (this.db.prepare("SELECT 1 FROM active_slot").get()) throw new ApiError(409, "slot_busy");
      const id = randomUUID();
      this.db
        .prepare("INSERT INTO sessions (id, provider_id, model_label, prompt, status, created_at) VALUES (?, ?, ?, ?, 'starting', ?)")
        .run(id, providerId, `${provider.name} / ${provider.model}`, prompt, Date.now());
      this.db.prepare("INSERT INTO active_slot (id, sessionId, providerId) VALUES (1, ?, ?)").run(id, providerId);
      return id;
    });
  }

  appendEvent(sessionId: string, type: string, data: unknown): number {
    return this.tx(() => {
      if (this.sessionRow(sessionId).finished_at !== null) throw new ApiError(409, "already_finished");
      return this.insertEvent(sessionId, type, data);
    });
  }

  setStatus(sessionId: string, status: "starting" | "running" | "waiting" | "cleaning"): number {
    return this.tx(() => {
      const session = this.sessionRow(sessionId);
      if (session.finished_at !== null) throw new ApiError(409, "already_finished");
      this.db.prepare("UPDATE sessions SET status = ? WHERE id = ?").run(status, sessionId);
      return this.insertEvent(sessionId, "run.status", { status, cleanup: session.cleanup });
    });
  }

  setSandboxId(sessionId: string, sandboxId: string): void {
    this.db.prepare("UPDATE sessions SET sandbox_id = ? WHERE id = ?").run(sandboxId, sessionId);
  }

  setDeadline(sessionId: string, deadline: number): void {
    this.db.prepare("UPDATE sessions SET deadline = ? WHERE id = ?").run(deadline, sessionId);
  }

  // Written before create is called: the label's creation time bounds the ambiguous-create wait.
  // Cleared (null) when the server definitely did not create anything. "create requested and no sandbox id" is the persisted ambiguity fact.
  setCreateRequestedAt(sessionId: string, at: number | null): void {
    this.db.prepare("UPDATE sessions SET create_requested_at = ? WHERE id = ?").run(at, sessionId);
  }

  setCleanupReason(sessionId: string, reason: CleanupReason | null): void {
    this.db.prepare("UPDATE sessions SET cleanup_reason = ? WHERE id = ?").run(reason, sessionId);
  }

  listUnfinished(): SessionRecord[] {
    const rows = this.db.prepare("SELECT * FROM sessions WHERE finished_at IS NULL ORDER BY created_at, rowid").all() as unknown as SessionRow[];
    return rows.map(toSession);
  }

  listCleanupPending(): SessionRecord[] {
    const rows = this.db
      .prepare("SELECT * FROM sessions WHERE finished_at IS NOT NULL AND cleanup = 'pending' ORDER BY created_at, rowid")
      .all() as unknown as SessionRow[];
    return rows.map(toSession);
  }

  // Terminal state, run.finished and (only when cleanup is done) slot release: one transaction.
  finish(sessionId: string, input: { outcome: "completed" | "failed" | "cancelled"; cleanup: Cleanup; errorCode: string | null; cleanupReason?: CleanupReason | null }): number {
    return this.tx(() => {
      const session = this.sessionRow(sessionId);
      if (session.finished_at !== null) throw new ApiError(409, "already_finished");
      const now = Date.now();
      const status = input.outcome === "completed" ? "completed" : input.outcome === "cancelled" ? "cancelled" : "failed";
      this.db
        .prepare("UPDATE sessions SET status = ?, outcome = ?, cleanup = ?, cleanup_reason = ?, error_code = ?, finished_at = ? WHERE id = ?")
        .run(status, input.outcome, input.cleanup, input.cleanup === "pending" ? (input.cleanupReason ?? null) : null, input.errorCode, now, sessionId);
      const open = this.db.prepare(
        "UPDATE pending_interactions SET status = 'cancelled' WHERE session_id = ? AND status IN ('pending','claimed') RETURNING request_id, kind"
      ).all(sessionId);
      for (const row of open) {
        this.insertEvent(sessionId, "interaction.resolved", { requestId: row.request_id, kind: row.kind, status: "cancelled" });
      }
      const seq = this.insertEvent(sessionId, "run.finished", {
        outcome: input.outcome,
        cleanup: input.cleanup,
        elapsedMs: now - session.created_at,
        errorCode: input.errorCode,
      });
      if (input.cleanup === "done") this.db.prepare("DELETE FROM active_slot WHERE sessionId = ?").run(sessionId);
      return seq;
    });
  }

  confirmCleanup(sessionId: string): void {
    this.tx(() => {
      const session = this.sessionRow(sessionId);
      if (session.finished_at === null) throw new ApiError(409, "not_finished");
      this.db.prepare("UPDATE sessions SET cleanup = 'done', cleanup_reason = NULL WHERE id = ?").run(sessionId);
      this.db.prepare("DELETE FROM active_slot WHERE sessionId = ?").run(sessionId);
    });
  }

  insertInteraction(sessionId: string, requestId: string, kind: string, decisions: string[], choices: unknown[], multiSelect = false, allowFreeText = false): void {
    this.db
      .prepare("INSERT INTO pending_interactions (session_id, request_id, kind, decisions, choices, multi_select, allow_free_text, status, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, 'pending', ?)")
      .run(sessionId, requestId, kind, JSON.stringify(decisions), JSON.stringify(choices), multiSelect ? 1 : 0, allowFreeText ? 1 : 0, Date.now());
  }

  getInteraction(sessionId: string, requestId: string): InteractionRecord | undefined {
    const row = this.db
      .prepare("SELECT request_id, kind, status, decisions, choices, multi_select, allow_free_text FROM pending_interactions WHERE session_id = ? AND request_id = ?")
      .get(sessionId, requestId) as
      | { request_id: string; kind: string; status: string; decisions: string; choices: string; multi_select: number; allow_free_text: number }
      | undefined;
    if (row === undefined) return undefined;
    return {
      requestId: row.request_id,
      kind: row.kind,
      status: row.status,
      decisions: JSON.parse(row.decisions) as string[],
      choices: JSON.parse(row.choices) as { id: string; label: string }[],
      multiSelect: row.multi_select === 1,
      allowFreeText: row.allow_free_text === 1,
    };
  }

  // Single-statement compare-and-set: of two racing callers exactly one sees changes === 1.
  moveInteraction(sessionId: string, requestId: string, from: string, to: string): boolean {
    const result = this.db
      .prepare("UPDATE pending_interactions SET status = ? WHERE session_id = ? AND request_id = ? AND status = ?")
      .run(to, sessionId, requestId, from);
    return Number(result.changes) === 1;
  }

  // Agent-reported resolution applies only while the request is still open.
  resolveInteraction(sessionId: string, requestId: string): boolean {
    const result = this.db
      .prepare("UPDATE pending_interactions SET status = 'resolved' WHERE session_id = ? AND request_id = ? AND status IN ('pending', 'claimed')")
      .run(sessionId, requestId);
    return Number(result.changes) === 1;
  }

  hasOpenInteraction(sessionId: string): boolean {
    return this.db.prepare("SELECT 1 FROM pending_interactions WHERE session_id = ? AND status IN ('pending', 'claimed') LIMIT 1").get(sessionId) !== undefined;
  }

  readEvents(sessionId: string, after: number, limit: number): StoredEvent[] {
    const rows = this.db
      .prepare("SELECT seq, type, data FROM events WHERE session_id = ? AND seq > ? ORDER BY seq LIMIT ?")
      .all(sessionId, after, limit) as unknown as { seq: number; type: string; data: string }[];
    return rows.map((r) => ({ seq: r.seq, type: r.type, data: JSON.parse(r.data) as unknown }));
  }

  listSessions(): SessionRecord[] {
    const rows = this.db.prepare("SELECT * FROM sessions ORDER BY created_at DESC, rowid DESC").all() as unknown as SessionRow[];
    return rows.map(toSession);
  }

  getSession(id: string): SessionRecord | undefined {
    const row = this.db.prepare("SELECT * FROM sessions WHERE id = ?").get(id) as SessionRow | undefined;
    return row === undefined ? undefined : toSession(row);
  }

  // Caller holds the transaction.
  private insertEvent(sessionId: string, type: string, data: unknown): number {
    const { next } = this.db
      .prepare("SELECT COALESCE(MAX(seq), 0) + 1 AS next FROM events WHERE session_id = ?")
      .get(sessionId) as { next: number };
    this.db
      .prepare("INSERT INTO events (session_id, seq, type, data, created_at) VALUES (?, ?, ?, ?, ?)")
      .run(sessionId, next, type, JSON.stringify(data), Date.now());
    return next;
  }

  private sessionRow(id: string): SessionRow {
    const row = this.db.prepare("SELECT * FROM sessions WHERE id = ?").get(id) as SessionRow | undefined;
    if (!row) throw new ApiError(404, "not_found");
    return row;
  }

  private row(id: string): ProviderRow {
    const row = this.db.prepare("SELECT * FROM providers WHERE id = ?").get(id) as ProviderRow | undefined;
    if (!row) throw new ApiError(404, "not_found");
    return row;
  }

  private assertNameFree(name: string, exceptId: string | null): void {
    const row = this.db.prepare("SELECT id FROM providers WHERE name = ?").get(name) as { id: string } | undefined;
    if (row && row.id !== exceptId) throw new ApiError(409, "duplicate_name");
  }

  private assertNotReserved(id: string): void {
    const row = this.db.prepare("SELECT 1 AS busy FROM active_slot WHERE providerId = ?").get(id);
    if (row) throw new ApiError(409, "provider_in_use");
  }

  // Check-and-write happen inside one IMMEDIATE transaction so a reservation cannot interleave.
  private tx<T>(fn: () => T): T {
    this.db.exec("BEGIN IMMEDIATE");
    try {
      const result = fn();
      this.db.exec("COMMIT");
      return result;
    } catch (err) {
      try {
        this.db.exec("ROLLBACK");
      } catch {
        // keep the original error
      }
      throw err;
    }
  }

  // AAD binds the ciphertext to its row id and endpoint: a swapped row or edited URL fails authentication.
  private encrypt(plaintext: string, id: string, baseUrl: string): { iv: Buffer; tag: Buffer; ct: Buffer } {
    const iv = randomBytes(12);
    const cipher = createCipheriv("aes-256-gcm", this.masterKey, iv, { authTagLength: 16 });
    cipher.setAAD(Buffer.from(id + "\n" + baseUrl));
    const ct = Buffer.concat([cipher.update(plaintext, "utf8"), cipher.final()]);
    return { iv, tag: cipher.getAuthTag(), ct };
  }

  private decrypt(row: ProviderRow): string {
    // Any authentication failure is fatal: no plaintext or partial fallback.
    try {
      if (row.api_key_tag?.length !== 16) throw new Error("bad tag");
      const decipher = createDecipheriv("aes-256-gcm", this.masterKey, row.api_key_iv as Uint8Array, { authTagLength: 16 });
      decipher.setAAD(Buffer.from(row.id + "\n" + row.base_url));
      decipher.setAuthTag(row.api_key_tag);
      return Buffer.concat([decipher.update(row.api_key_ct as Uint8Array), decipher.final()]).toString("utf8");
    } catch {
      throw new Error("stored provider key is unreadable");
    }
  }
}

function toSession(row: SessionRow): SessionRecord {
  return {
    id: row.id,
    providerId: row.provider_id,
    modelLabel: row.model_label,
    prompt: row.prompt,
    status: row.status,
    outcome: row.outcome,
    cleanup: row.cleanup,
    cleanupReason: row.cleanup_reason ?? null,
    errorCode: row.error_code,
    sandboxId: row.sandbox_id,
    deadline: row.deadline,
    createRequestedAt: row.create_requested_at,
    createdAt: row.created_at,
    finishedAt: row.finished_at,
    profile: row.profile ?? "chat",
    achlRunId: row.achl_run_id ?? null,
  };
}

function toPublic(row: ProviderRow): PublicProvider {
  return {
    id: row.id,
    name: row.name,
    baseUrl: row.base_url,
    model: row.model,
    hasKey: row.api_key_ct !== null,
    envManaged: row.env_managed === 1,
  };
}
